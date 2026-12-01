//! The writes of claims: a standing claim and a value of how a person wants to be spoken to. Each states ONE claim
//! of Memory's through Memory's move, about the subject's entity, put in the same batch.

use crate::expression;
use crate::forms::{ClaimState, ExpressionChange, ExpressionWritten, SaidBy, StandingClaimArgs, StandingWritten, predicates};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{EntityId, MemoryCalls, NewClaim, NewEntity, Source, Stake, TABLE_CLAIM, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Moment, Window, level};
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, View, Want};
use core_pack_api::{ActContext, Answer};

/// The most sources one claim names: a ceiling in code that keeps the act's reads bounded, set high; no policy.
pub const SOURCES_MAX: usize = 4096;

/// What a write of a claim needs from the body.
pub struct ClaimWrite<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub memory: &'a dyn MemoryCalls,
    pub subject_kind: &'a KindDecl,
}

/// Who writes and how much hangs on it, by the verb. The class is the verb's word, not a proved fact: the body is
/// handed no writer class (need W1); when the core hands it, `class` is read from the act instead.
struct Stance {
    class: WriterClass,
    source: Source,
    stake: Stake,
}

/// The stance of each verb that states a claim.
fn stance(verb: &Name, cx: &ActContext, subject: &Id) -> Stance {
    let own = &cx.actor.id == subject;
    if verb == &verbs::STANDING_PROPOSE {
        // An agent about itself: something critical hangs on it, so Memory holds it at birth for a person's accept.
        // CHOICE[persona-5]: no floor of rounds and no bound on how fast an identity may change; an accept alone.
        Stance { class: WriterClass::Agent, source: Source::Generated, stake: Stake::Critical }
    } else if verb == &verbs::STANDING_SET {
        Stance { class: WriterClass::Human, source: Source::UserStated, stake: Stake::Ordinary }
    } else if verb == &verbs::EXPRESSION_PROPOSE {
        // CHOICE[persona-4]: what a miner infers is a proposal the person accepts.
        Stance { class: WriterClass::Agent, source: Source::Inferred, stake: Stake::Critical }
    } else if own {
        // A person's own word lands as stated.
        Stance { class: WriterClass::Human, source: Source::UserStated, stake: Stake::Ordinary }
    } else {
        // CHOICE[persona-4]: what an agent notices while it talks with that person lands as observed and goes ahead.
        Stance { class: WriterClass::Agent, source: Source::Observed, stake: Stake::Ordinary }
    }
}

impl ClaimWrite<'_> {
    /// `persona.standing.propose` and `persona.standing.set`.
    pub fn standing(&self, verb: &Name, kind: &KindDecl, args: StandingClaimArgs) -> Result<Answer, Refusal> {
        if args.text.trim().is_empty() {
            return Err(Refusal::new(words::VALUE_REFUSED, "a standing claim has words"));
        }
        if verb == &verbs::STANDING_PROPOSE && args.agent != self.cx.actor.id {
            return Err(Refusal::new(words::VALUE_REFUSED, "an agent proposes a standing claim about itself only"));
        }
        let stance = stance(verb, self.cx, &args.agent);
        let (claim, state) = self.state(kind, args.agent, predicates::STANDING, args.text, self.cx.at, args.sources, stance)?;
        written(&StandingWritten { claim: claim.0, state }, claim.1)
    }

    /// `persona.expression.set` and `persona.expression.propose`.
    pub fn expression(&self, verb: &Name, kind: &KindDecl, args: ExpressionChange) -> Result<Answer, Refusal> {
        let (predicate, value) = expression::to_claim(&args.value)?;
        let from = expression::holds_from(args.from, self.cx.at)?;
        let stance = stance(verb, self.cx, &args.subject);
        debug_assert!(expression::said_by(stance.source).is_some_and(|s| s != SaidBy::Inferred || verb == &verbs::EXPRESSION_PROPOSE));
        let (claim, state) = self.state(kind, args.subject, predicate, value, from, args.sources, stance)?;
        written(&ExpressionWritten { claim: claim.0, state }, claim.1)
    }

    /// States the claim about the subject's entity, put again in the same batch. The entity is made from the subject's
    /// id AND the act's place: one entity for one person or agent at one place, so a write stays at the place it was
    /// judged at (an agent's standing at two worlds is two entities, each at its world). Answers the claim's key, the
    /// batch and its state.
    #[allow(clippy::too_many_arguments)]
    fn state(&self, kind: &KindDecl, subject: Id, predicate: Name, value: String, from: Moment, sources: Vec<RowKey>, stance: Stance) -> Result<((RowKey, Batch), ClaimState), Refusal> {
        if sources.len() > SOURCES_MAX {
            return Err(Refusal::new(words::VALUE_REFUSED, format!("a claim names at most {SOURCES_MAX} sources (the ceiling SOURCES_MAX)")));
        }
        let cx = WriteContext { writer: Writer { id: self.cx.actor.id, class: stance.class }, at: self.cx.at };
        let entity = NewEntity {
            origin: [subject.to_stored().as_slice(), &postcard::to_allocvec(&self.cx.place).expect("plain data encodes")].concat(),
            place: self.cx.place,
            label: String::new(),
            fields: Default::default(),
            level: level::PRIVATE,
            document: None,
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let claim = NewClaim {
            // Memory sets the subject to the entity put in the same move.
            subject: EntityId::of(&[]),
            predicate,
            value,
            holds: Window { from: Some(from), until: None },
            place: self.cx.place,
            source: stance.source,
            stake: stance.stake,
            level: level::PRIVATE,
            written_from: sources,
            origin: self.cx.act.to_stored().to_vec(),
        };
        let (_, _, batch) = self.memory.put_entity_with_claims(self.view, self.subject_kind, &cx, entity, vec![(kind, claim)])?;
        let key = claim_put(&batch).ok_or_else(|| Refusal::new(words::NO_SUCH_ROW, "Memory's move put no claim"))?;
        // Memory's birth rule (`approval_at_birth`): an agent's claim on which something critical hangs is held.
        // NEED[C1]: a claim held beside a person's word is held too, and a body cannot read the state back.
        let state = if stance.class == WriterClass::Agent && stance.stake == Stake::Critical { ClaimState::Proposed } else { ClaimState::Live };
        Ok(((key, batch), state))
    }
}


/// The key of the claim a batch puts.
fn claim_put(batch: &Batch) -> Option<RowKey> {
    batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key.table == TABLE_CLAIM && draft.kind != kinds::SUBJECT => Some(draft.key.clone()),
        _ => None,
    })
}

/// A write's answer: ids and states, never words.
fn written<T: serde::Serialize>(output: &T, batch: Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(output).expect("plain data encodes"), batch, ..Answer::default() })
}
