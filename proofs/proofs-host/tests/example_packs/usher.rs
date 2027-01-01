//! Nested admission and host-provided act facts, through the same compiled pack.

use super::{Act, Example, answer, installed, library};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach, powers};
use core_pack_api::decls::people::{InvitationArgs, InviteArgs, Invited, PersonId, PersonKind};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, Shape};
use core_pack_api::{
    ActInput, ActRun, Answer, BodyForm, Callers, CoreCalls, Declaration, EffectDecl, GrantAsked, HeldAct, InnerCall,
    Undo, VerbDecl, Version, WorkDecl,
};
use proofs_host::{Vault, openings::plain};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("usher");
pub const OWNERS: Name = Name::new("usher.owners");
pub const ADMIT_AGENT: Name = Name::new("usher.admit_agent");
pub const OWNERS_THROUGH: Name = Name::new("usher.owners_through");
pub const BIND: Name = Name::new("usher.bind");
pub const ACT_FACTS: Name = Name::new("usher.act_facts");
pub const ACT_FACTS_THROUGH: Name = Name::new("usher.act_facts_through");
pub const BIND_DRAWN: Name = Name::new("usher.bind_drawn");
pub const KEEP_NUMBER: Name = Name::new("usher.keep_number");
pub const DRAWN_CHANGED: Name = Name::new("usher.drawn_changed");
pub const START_RUN: Name = Name::new("usher.start_run");
pub const RUN: Name = Name::new("usher.run");
pub const RUN_SEEN: Name = Name::new("usher.run_seen");
const EFFECT_ADMISSIONS: Name = Name::new("usher.admissions");

// The core's own verbs, by the names their owners declare.
const PEOPLE_INVITE: Name = Name::new("people.invite");
const PEOPLE_ACCEPT: Name = Name::new("people.accept");
const GRANT_GIVE: Name = Name::new("grant.give");
const SETTING_SET: Name = Name::new("setting.set");
const UNREADABLE: Name = Name::new("usher.unreadable");

/// What the Gate handed one act of `usher`: two random draws, the time its body had taken at two reads (`None`:
/// not measured here), and the pack whose body called it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActFacts {
    pub drawn: [[u8; 32]; 2],
    pub spent: Option<(u64, u64)>,
    pub calling_pack: Option<Name>,
    pub run: Option<ActRun>,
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
        VerbDecl::write(
            ADMIT_AGENT,
            Name::new("usher.agent"),
            Name::new("usher.person"),
            class.clone(),
            Undo::Unstated,
            &[EFFECT_ADMISSIONS],
        ),
        VerbDecl::write(
            BIND,
            Name::new("usher.key_value"),
            Name::new("usher.in_force"),
            class.clone(),
            Undo::Unstated,
            &[EFFECT_ADMISSIONS],
        ),
        VerbDecl::read(ACT_FACTS, Name::new("usher.nothing"), Name::new("usher.act_facts")),
        VerbDecl::read(ACT_FACTS_THROUGH, Name::new("usher.nothing"), Name::new("usher.act_facts_and_draw")),
        VerbDecl::write(
            BIND_DRAWN,
            Name::new("usher.nothing"),
            Name::new("usher.number"),
            class,
            Undo::Unstated,
            &[EFFECT_ADMISSIONS],
        ),
        VerbDecl::write(
            KEEP_NUMBER,
            Name::new("usher.number"),
            Name::new("usher.number"),
            Name::new("checkin.class.outbound_send"),
            Undo::OneWay,
            &[EFFECT_ADMISSIONS],
        ),
    ];
    d.verbs.push(VerbDecl::write(
        START_RUN,
        Name::new("usher.key"),
        Name::new("usher.nothing"),
        Name::new("checkin.class.reversible_work"),
        Undo::Unstated,
        &[EFFECT_ADMISSIONS],
    ));
    let run = VerbDecl::write(
        RUN,
        Name::new("usher.work_try"),
        Name::new("usher.nothing"),
        Name::new("checkin.class.standing_grant_work"),
        Undo::Unstated,
        &[EFFECT_ADMISSIONS],
    );
    d.verbs.push(VerbDecl { callers: Callers::CoreOnly, ..run });
    d.work = vec![WorkDecl::new(RUN)];
    d.kinds = vec![KindDecl::new(RUN_SEEN, RUN_SEEN, Shape::Table)];
    d.words.error_words = vec![UNREADABLE, DRAWN_CHANGED];
    // The pack is on the way of every nested call: it asks for the power of each verb it calls.
    d.grant_asked = GrantAsked {
        powers: [
            OWNERS,
            ADMIT_AGENT,
            BIND,
            ACT_FACTS,
            BIND_DRAWN,
            KEEP_NUMBER,
            START_RUN,
            RUN,
            PEOPLE_INVITE,
            PEOPLE_ACCEPT,
            GRANT_GIVE,
            SETTING_SET,
            powers::READ,
        ]
        .into_iter()
        .collect(),
    };
    d
}

pub fn vault() -> Vault {
    let mut vault = installed([library::body(), Example(declaration(), call)]);
    vault.never_ask_for_reversible_work();
    vault
}

fn unreadable<E>(_: E) -> Refusal {
    Refusal::new(UNREADABLE, "the bytes do not read as their form")
}

fn nested<T: Serialize>(core: &dyn CoreCalls, verb: &Name, form: &T) -> Result<Result<Vec<u8>, HeldAct>, Refusal> {
    match core.call_verb(verb, &plain(form).encode()) {
        InnerCall::Done(output) => Ok(Ok(output)),
        InnerCall::Held(held) => Ok(Err(held)),
        InnerCall::DoneNotAtHand(_) => {
            Err(Refusal::new(UNREADABLE, "the answer of an inner act that is done is not at hand"))
        }
        InnerCall::Refused(refusal) => Err(refusal),
    }
}

fn call(Act { name, input, core, .. }: Act<'_>) -> Result<Answer, Refusal> {
    if name == &ACT_FACTS {
        return Ok(answer(&act_facts(core)?, Batch::new()));
    }
    assert_eq!(name, &ADMIT_AGENT);
    let frame: ActInput = postcard::from_bytes(input).map_err(unreadable)?;
    let (label, reads_at): (String, Place) = postcard::from_bytes(&frame.args).map_err(unreadable)?;
    let invited: Invited = match nested(
        core,
        &PEOPLE_INVITE,
        &InviteArgs {
            kind: PersonKind::Agent,
            by_link: label.starts_with("link:"),
            label,
            lasts: 86_400_000,
            asks_account: false,
        },
    )? {
        Ok(output) => postcard::from_bytes(&output).map_err(unreadable)?,
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let agent: PersonId = match nested(core, &PEOPLE_ACCEPT, &InvitationArgs { invitation: invited.invitation })? {
        Ok(output) => postcard::from_bytes(&output).map_err(unreadable)?,
        Err(held) => return Ok(Answer::waiting_on(held)),
    };
    let give = Give::new(
        Holder::person(agent),
        None,
        [powers::READ].into_iter().collect(),
        Reach::At(reads_at),
        GrantKind::Ordinary,
    );
    match nested(core, &GRANT_GIVE, &give)? {
        Ok(_) => Ok(answer(&agent, Batch::new())),
        Err(held) => Ok(Answer::waiting_on(held)),
    }
}
