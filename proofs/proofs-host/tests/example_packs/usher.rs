//! The example pack `usher`, built from a pack's seat: it names `core-pack-api` and nothing else of the core.
//!
//! It does three things a pack could not do before the fan-out's contract pieces:
//! - it asks WHO THE VAULT'S OWNERS ARE and whether its act's proved actor is one (`CoreCalls::owners`,
//!   `ActContext::actor_is_owner`; the packs' needs CRIT-OWNER and HEALTH-OWNER-ID), reading no row of People's;
//! - it ADMITS AN AGENT by nested calls of the core's own verbs, building each input from the forms the contract
//!   names (`decls::people::InviteArgs`, `InvitationArgs`, `decls::grant::Give`; the packs' need ADEF-NEW-2);
//! - it SETS AND READS A SETTING OF ANOTHER PACK the same way (`decls::setting::SlotValue`, `ValueInForce`; the
//!   packs' need TRAIN-N1).
//! - it reads WHAT THE GATE HANDS ITS ACT of its own: random bytes, the time its body has taken and the pack whose
//!   body called it (`CoreCalls::act_random`, `act_spent_micros`, `calling_pack`; the packs' needs HEALTH-RANDOM,
//!   ESIGN-LINK, RANK-N2, TASKS-CALLER-PACK), and in a try of its own work the run it belongs to and who started it
//!   (`CoreCalls::run_of_act`; need CRIT-RUN-ACTOR).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::{InvitationArgs, InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::decls::setting::{SettingPlace, SlotValue, Value, ValueInForce};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, ActRun, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HeldAct, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version, WorkDecl, WorkTry};
use proofs_host::calling_pack;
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
/// A read: what the Gate hands this act of its own ([`ActFacts`]).
pub const ACT_FACTS: Name = Name::new("usher.act_facts");
/// A read: [`ACT_FACTS`] called by this pack's body inside the caller's act, answered with the calling act's own
/// first draw: `(ActFacts, [u8; 32])`.
pub const ACT_FACTS_THROUGH: Name = Name::new("usher.act_facts_through");
/// A write: hands a number made from the act's first random draw ([`drawn_number`]) to a nested call of
/// [`KEEP_NUMBER`] and answers the number. Refused `usher.drawn_changed` when the inner act answers another number
/// than this run drew.
pub const BIND_DRAWN: Name = Name::new("usher.bind_drawn");
/// A ONE-WAY write of the class of an outbound send, so it asks: answers the number it is handed, writes nothing.
pub const KEEP_NUMBER: Name = Name::new("usher.keep_number");
pub const DRAWN_CHANGED: Name = Name::new("usher.drawn_changed");
/// [`BIND_DRAWN`] is refused with it when `called_by_a_body` and `calling_pack` disagree.
pub const CALLER_UNSAID: Name = Name::new("usher.caller_unsaid");
/// A write: enqueues one piece of the work [`RUN`] under the key it is handed.
pub const START_RUN: Name = Name::new("usher.start_run");
/// The kind of work [`START_RUN`] enqueues, and its entry: it keeps, in one row of [`RUN_SEEN`] under the work's key,
/// the run its own act is told and the run [`ACT_FACTS`] is told when the entry's body calls it.
pub const RUN: Name = Name::new("usher.run");
/// The start of a work's key for which [`RUN`]'s body calls `caller.call` of the pack `caller` (which calls
/// [`ACT_FACTS`]) instead of [`ACT_FACTS`]: what an act of ANOTHER pack's verb hands on of the run.
pub const ACROSS: &str = "across-";
/// The kind and table of the rows [`RUN`] keeps: `(Option<ActRun>, Option<ActRun>)`.
pub const RUN_SEEN: Name = Name::new("usher.run_seen");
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

/// What the Gate handed one act of `usher`: two random draws, the time its body had taken at two reads (`None`:
/// not measured here), and the pack whose body called it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActFacts {
    pub drawn: [[u8; 32]; 2],
    pub spent: Option<(u64, u64)>,
    pub calling_pack: Option<Name>,
    pub run: Option<ActRun>,
}

/// The number [`BIND_DRAWN`] makes from a draw.
pub fn drawn_number(drawn: &[u8; 32]) -> i64 {
    15 + i64::from(u16::from_le_bytes([drawn[0], drawn[1]]))
}

fn act_facts(core: &dyn CoreCalls) -> Result<ActFacts, Refusal> {
    let drawn = [core.act_random()?, core.act_random()?];
    let spent = match (core.act_spent_micros(), core.act_spent_micros()) {
        (Ok(first), Ok(second)) => Some((first, second)),
        _ => None,
    };
    Ok(ActFacts { drawn, spent, calling_pack: core.calling_pack(), run: core.run_of_act() })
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
        VerbDecl::write(BIND, Name::new("usher.key_value"), Name::new("usher.in_force"), class.clone(), Undo::Unstated, &[EFFECT_ADMISSIONS]),
        VerbDecl::read(ACT_FACTS, Name::new("usher.nothing"), Name::new("usher.act_facts")),
        VerbDecl::read(ACT_FACTS_THROUGH, Name::new("usher.nothing"), Name::new("usher.act_facts_and_draw")),
        VerbDecl::write(BIND_DRAWN, Name::new("usher.nothing"), Name::new("usher.number"), class, Undo::Unstated, &[EFFECT_ADMISSIONS]),
        VerbDecl::write(KEEP_NUMBER, Name::new("usher.number"), Name::new("usher.number"), Name::new("checkin.class.outbound_send"), Undo::OneWay, &[EFFECT_ADMISSIONS]),
    ];
    d.verbs.push(VerbDecl::write(START_RUN, Name::new("usher.key"), Name::new("usher.nothing"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT_ADMISSIONS]));
    let run = VerbDecl::write(RUN, Name::new("usher.work_try"), Name::new("usher.nothing"), Name::new("checkin.class.standing_grant_work"), Undo::Unstated, &[EFFECT_ADMISSIONS]);
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..run });
    d.work = vec![WorkDecl::new(RUN)];
    d.kinds = vec![KindDecl::new(RUN_SEEN, RUN_SEEN, Shape::Table)];
    d.words.error_words = vec![UNREADABLE, DRAWN_CHANGED];
    // The pack is on the way of every nested call: it asks for the power of each verb it calls.
    d.grant_asked = GrantAsked { powers: [OWNERS, ADMIT_AGENT, BIND, ACT_FACTS, BIND_DRAWN, KEEP_NUMBER, START_RUN, RUN, PEOPLE_INVITE, PEOPLE_ACCEPT, GRANT_GIVE, SETTING_SET, powers::READ].into_iter().collect() };
    d
}

pub fn body() -> Usher {
    Usher(declaration())
}

/// The body compiled with another declaration of the pack.
pub fn body_of(declaration: Declaration) -> Usher {
    Usher(declaration)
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
        if name == &ACT_FACTS {
            return done(&act_facts(core)?);
        }
        if name == &ACT_FACTS_THROUGH {
            let own = core.act_random()?;
            return match nested(core, &ACT_FACTS, &())? {
                Ok(output) => done(&(postcard::from_bytes::<ActFacts>(&output).map_err(unreadable)?, own)),
                Err(held) => Ok(Answer::waiting_on(held)),
            };
        }
        if name == &BIND_DRAWN {
            if core.called_by_a_body() != core.calling_pack().is_some() {
                return Err(Refusal::new(CALLER_UNSAID, "the act is told a body called it and no pack whose body did"));
            }
            let number = drawn_number(&core.act_random()?);
            return match nested(core, &KEEP_NUMBER, &number)? {
                Ok(output) if postcard::from_bytes::<i64>(&output).map_err(unreadable)? == number => done(&number),
                Ok(_) => Err(Refusal::new(DRAWN_CHANGED, "the inner act answered another number than this run drew")),
                Err(held) => Ok(Answer::waiting_on(held)),
            };
        }
        if name == &START_RUN {
            let key: String = args(input)?;
            return Ok(Answer::default().enqueuing(RUN, key.as_bytes(), Vec::new()));
        }
        if name == &RUN {
            let handed = WorkTry::read(input)?;
            // A key under [`ACROSS`]: the body calls `caller.call` of the pack `caller`, which calls ACT_FACTS.
            let across = handed.key.starts_with(ACROSS.as_bytes());
            let verb = if across { calling_pack::CALL } else { ACT_FACTS };
            let inner: ActFacts = match nested(core, &verb, &())? {
                Ok(output) if across => postcard::from_bytes(&postcard::from_bytes::<calling_pack::Called>(&output).map_err(unreadable)?.done.unwrap_or_default()).map_err(unreadable)?,
                Ok(output) => postcard::from_bytes(&output).map_err(unreadable)?,
                Err(held) => return Ok(Answer::waiting_on(held)),
            };
            let seen = (core.run_of_act(), inner.run);
            return Ok(Answer { batch: Batch::new().put(Draft::of(RowKey::new(RUN_SEEN, handed.key), RUN_SEEN, cx.place, &seen)), ..Answer::default() });
        }
        if name == &KEEP_NUMBER {
            return done(&args::<i64>(input)?);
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
