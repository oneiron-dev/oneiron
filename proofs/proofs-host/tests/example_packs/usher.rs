//! The example pack `usher`, built from a pack's seat: it names `core-pack-api` and nothing else of the core.
//!
//! It does three things a pack could not do before the fan-out's contract pieces:
//! - it asks WHO THE VAULT'S OWNERS ARE and whether its act's proved actor is one (`CoreCalls::owners`,
//!   `ActContext::actor_is_owner`; the packs' needs CRIT-OWNER and HEALTH-OWNER-ID), reading no row of People's;
//! - it ADMITS AN AGENT by nested calls of the core's own verbs, building each input from the forms the contract
//!   names (`decls::people::InviteArgs`, `InvitationArgs`, `decls::grant::Give`; the packs' need ADEF-NEW-2);
//! - it SETS AND READS A SETTING OF ANOTHER PACK the same way (`decls::setting::SlotValue`, `ValueInForce`; the
//!   packs' need TRAIN-N1).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::{InvitationArgs, InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value, ValueInForce};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("usher");
/// A read: what the core tells this act of the vault's Owners ([`OwnersSeen`]).
pub const OWNERS: Name = Name::new("usher.owners");
/// A write: invites an agent, accepts the invitation and gives the agent the power to read at a place. Input:
/// the agent's label and that place. Output: the agent's id.
pub const ADMIT_AGENT: Name = Name::new("usher.admit_agent");
/// A read: what [`OWNERS`] answers when this pack's body calls it inside the caller's act.
pub const OWNERS_THROUGH: Name = Name::new("usher.owners_through");
/// A write: sets a Setting at the vault and reads it back. Input: the key and the value. Output: [`ValueInForce`].
pub const BIND: Name = Name::new("usher.bind");
const EFFECT_ADMISSIONS: Name = Name::new("usher.admissions");

// The core's own verbs, by the names their owners declare.
const PEOPLE_INVITE: Name = Name::new("people.invite");
const PEOPLE_ACCEPT: Name = Name::new("people.accept");
const GRANT_GIVE: Name = Name::new("grant.give");
const SETTING_SET: Name = Name::new("setting.set");
const SETTING_READ: Name = Name::new("setting.read");
const UNREADABLE: Name = Name::new("usher.unreadable");

/// What a body is told of the Owners.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OwnersSeen {
    pub actor_is_owner: bool,
    pub owners: Vec<Id>,
    /// What the core says of how the call came (`CoreCalls::called_by_a_body`).
    pub called_by_a_body: bool,
}

pub fn declaration() -> Declaration {
    let class = Name::new("checkin.class.reversible_work");
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT_ADMISSIONS, guarded: false }];
    d.verbs = vec![
        VerbDecl::read(OWNERS, Name::new("usher.nothing"), Name::new("usher.owners_seen")),
        VerbDecl::read(OWNERS_THROUGH, Name::new("usher.nothing"), Name::new("usher.owners_seen")),
        VerbDecl::write(ADMIT_AGENT, Name::new("usher.agent"), Name::new("usher.person"), class.clone(), Undo::Unstated, &[EFFECT_ADMISSIONS]),
        VerbDecl::write(BIND, Name::new("usher.key_value"), Name::new("usher.in_force"), class, Undo::Unstated, &[EFFECT_ADMISSIONS]),
    ];
    d.words.error_words = vec![UNREADABLE];
    // The pack is on the way of every nested call: it asks for the power of each verb it calls.
    d.grant_asked = GrantAsked { powers: [OWNERS, ADMIT_AGENT, BIND, PEOPLE_INVITE, PEOPLE_ACCEPT, GRANT_GIVE, SETTING_SET, powers::READ].into_iter().collect() };
    d
}

pub fn body() -> Usher {
    Usher(declaration())
}

pub struct Usher(Declaration);

fn unreadable<E>(_: E) -> Refusal {
    Refusal::new(UNREADABLE, "the bytes do not read as their form")
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let frame: ActInput = postcard::from_bytes(input).map_err(unreadable)?;
    postcard::from_bytes(&frame.args).map_err(unreadable)
}

/// One nested call of a core verb with `form` as its arguments: its output, or the act it waits on.
fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, form: &T) -> Result<Result<Vec<u8>, HeldAct>, Refusal> {
    let input = ActInput { args: postcard::to_allocvec(form).expect("plain data"), ..ActInput::default() }.encode();
    match core.call_verb(verb, &input) {
        InnerCall::Done(output) => Ok(Ok(output)),
        InnerCall::Held(held) => Ok(Err(held)),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(UNREADABLE, "the answer of an inner act that is done is not at hand")),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

fn done<T: Serialize>(output: &T) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data"), batch: Batch::new(), ..Answer::default() })
}

impl CompiledBody for Usher {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &OWNERS {
            return done(&OwnersSeen { actor_is_owner: cx.actor_is_owner(&core.owners()?), owners: core.owners()?, called_by_a_body: core.called_by_a_body() });
        }
        if name == &OWNERS_THROUGH {
            return match nested(core, &OWNERS, &())? {
                Ok(output) => Ok(Answer { output, ..Answer::default() }),
                Err(held) => Ok(Answer::waiting_on(held)),
            };
        }
        if name == &BIND {
            let (key, value): (Name, Value) = args(input)?;
            if let Err(held) = nested(core, &SETTING_SET, &SlotValue { key: key.clone(), place: SettingPlace::Vault, value })? {
                return Ok(Answer::waiting_on(held));
            }
            return match nested(core, &SETTING_READ, &key)? {
                Ok(output) => done(&postcard::from_bytes::<ValueInForce>(&output).map_err(unreadable)?),
                Err(held) => Ok(Answer::waiting_on(held)),
            };
        }
        let (label, reads_at): (String, Place) = args(input)?;
        let invited: Invited = match nested(core, &PEOPLE_INVITE, &InviteArgs { kind: PersonKind::Agent, by_link: label.starts_with("link:"), label, lasts: 86_400_000, asks_account: false })? {
            Ok(output) => postcard::from_bytes(&output).map_err(unreadable)?,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let agent: PersonId = match nested(core, &PEOPLE_ACCEPT, &InvitationArgs { invitation: invited.invitation })? {
            Ok(output) => postcard::from_bytes(&output).map_err(unreadable)?,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let give = Give::new(Holder::person(agent), None, [powers::READ].into_iter().collect(), Reach::At(reads_at), GrantKind::Ordinary);
        match nested(core, &GRANT_GIVE, &give)? {
            Ok(_) => done(&agent),
            Err(held) => Ok(Answer::waiting_on(held)),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
